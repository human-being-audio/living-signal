use std::{
    fmt,
    ops::{Deref, Index, IndexMut},
    slice,
    sync::{Arc, OnceLock},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Something that a song has many of.
pub trait Part: Clone + PartialEq + fmt::Debug {
    /// What is worked out from it again and again, if anything is.
    type Made: Clone + fmt::Debug;
}

/// The parts of one kind in a song. Copies of a list share every part until it is
/// changed in one of them, so a copy costs next to nothing.
///
/// Asking for a part to change it is what separates it, even if it then stays as
/// it is. So look first.
pub struct List<T: Part>(Vec<Arc<Shared<T>>>);

/// Read one part as it was when a view or a job asked for it.
/// Other parts remain free to change in place.
#[derive(Clone, Debug)]
pub struct PartRef<T: Part>(Arc<Shared<T>>);

impl<T: Part> Deref for PartRef<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0.part
    }
}

#[derive(Debug)]
struct Shared<T: Part> {
    part: T,
    /// What was worked out from the part as it is now.
    made: OnceLock<T::Made>,
}

impl<T: Part> Shared<T> {
    fn new(part: T) -> Arc<Self> {
        let made = OnceLock::new();
        Arc::new(Self { part, made })
    }

    /// The part to change, away from every other copy.
    fn own(this: &mut Arc<Self>) -> &mut T {
        if Arc::get_mut(this).is_none() {
            *this = Self::new(this.part.clone());
        }
        // Nobody else has it now, so this makes no other copy.
        let own = Arc::make_mut(this);
        own.made = OnceLock::new();
        &mut own.part
    }
}

impl<T: Part> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self {
            part: self.part.clone(),
            made: OnceLock::new(),
        }
    }
}

impl<T: Part> List<T> {
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn iter(&self) -> Iter<'_, T> {
        self.into_iter()
    }

    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> + ExactSizeIterator {
        self.0.iter_mut().map(Shared::own)
    }

    #[must_use]
    pub fn get(&self, at: usize) -> Option<&T> {
        self.0.get(at).map(|shared| &shared.part)
    }

    /// Hold the current version of one part without copying the list.
    #[must_use]
    pub fn hold(&self, at: usize) -> Option<PartRef<T>> {
        self.0.get(at).map(|part| PartRef(Arc::clone(part)))
    }

    pub fn get_mut(&mut self, at: usize) -> Option<&mut T> {
        self.0.get_mut(at).map(Shared::own)
    }

    #[must_use]
    pub fn last(&self) -> Option<&T> {
        self.0.last().map(|shared| &shared.part)
    }

    pub fn push(&mut self, part: T) {
        self.0.push(Shared::new(part));
    }

    /// Keep the parts a gesture touches without copying their contents.
    pub(crate) fn only(&self, indices: &[usize]) -> Self {
        Self(indices.iter().map(|&i| Arc::clone(&self.0[i])).collect())
    }

    /// Put prepared parts back at their current places.
    pub(crate) fn share_into(&mut self, indices: &[usize], parts: &Self) {
        for (&i, part) in indices.iter().zip(&parts.0) {
            self.0[i] = Arc::clone(part);
        }
    }

    pub fn pop(&mut self) -> Option<T> {
        self.0.pop().map(take)
    }

    /// # Panics
    /// The place is after the end.
    pub fn insert(&mut self, at: usize, part: T) {
        self.0.insert(at, Shared::new(part));
    }

    /// # Panics
    /// There is no such part.
    pub fn remove(&mut self, at: usize) -> T {
        take(self.0.remove(at))
    }

    pub(crate) fn made_at(
        &self,
        index: usize,
        make: impl FnOnce(&T) -> T::Made,
    ) -> Option<&T::Made> {
        let shared = self.0.get(index)?;
        Some(shared.made.get_or_init(|| make(&shared.part)))
    }

    /// What was worked out from every part, and only from those that have changed
    /// since the last time.
    pub(crate) fn made<'a>(
        &'a self,
        make: impl Fn(&T) -> T::Made + 'a,
    ) -> impl Iterator<Item = &'a T::Made> {
        let all = self.0.iter();
        all.map(move |shared| shared.made.get_or_init(|| make(&shared.part)))
    }
}

fn take<T: Part>(shared: Arc<Shared<T>>) -> T {
    match Arc::try_unwrap(shared) {
        Ok(shared) => shared.part,
        Err(shared) => shared.part.clone(),
    }
}

impl<T: Part> Clone for List<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Part> Default for List<T> {
    fn default() -> Self {
        Self(vec![])
    }
}

impl<T: Part> PartialEq for List<T> {
    fn eq(&self, other: &Self) -> bool {
        let mut pairs = self.0.iter().zip(&other.0);
        let same =
            |(a, b): (&Arc<Shared<T>>, &Arc<Shared<T>>)| Arc::ptr_eq(a, b) || a.part == b.part;
        self.len() == other.len() && pairs.all(same)
    }
}

impl<T: Part> fmt::Debug for List<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self).finish()
    }
}

impl<T: Part> Index<usize> for List<T> {
    type Output = T;

    fn index(&self, at: usize) -> &T {
        &self.0[at].part
    }
}

impl<T: Part> IndexMut<usize> for List<T> {
    fn index_mut(&mut self, at: usize) -> &mut T {
        Shared::own(&mut self.0[at])
    }
}

impl<T: Part> From<Vec<T>> for List<T> {
    fn from(parts: Vec<T>) -> Self {
        parts.into_iter().collect()
    }
}

impl<T: Part> FromIterator<T> for List<T> {
    fn from_iter<I: IntoIterator<Item = T>>(parts: I) -> Self {
        Self(parts.into_iter().map(Shared::new).collect())
    }
}

/// Every part of a list.
#[derive(Debug)]
pub struct Iter<'a, T: Part>(slice::Iter<'a, Arc<Shared<T>>>);

impl<T: Part> Clone for Iter<'_, T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<'a, T: Part> Iterator for Iter<'a, T> {
    type Item = &'a T;

    fn next(&mut self) -> Option<&'a T> {
        self.0.next().map(|shared| &shared.part)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<T: Part> DoubleEndedIterator for Iter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|shared| &shared.part)
    }
}

impl<T: Part> ExactSizeIterator for Iter<'_, T> {}

impl<'a, T: Part> IntoIterator for &'a List<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;

    fn into_iter(self) -> Iter<'a, T> {
        Iter(self.0.iter())
    }
}

impl<T: Part + Serialize> Serialize for List<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_seq(self)
    }
}

impl<'de, T: Part + Deserialize<'de>> Deserialize<'de> for List<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Vec::<T>::deserialize(from).map(Self::from)
    }
}
