"""Deliberate architectural regressions. No source tree is rewritten."""

import unittest

from boundaries import Dependency, Package, check_package


def dependency(
    name: str,
    kind: str | None = None,
    *,
    rename: str | None = None,
    target: str | None = None,
    optional: bool = False,
) -> Dependency:
    return {"name": name, "kind": kind, "rename": rename, "target": target, "optional": optional}


def check(
    package: str,
    *dependencies: Dependency,
    inherits: bool = True,
    publish: bool = False,
) -> list[str]:
    manifest = {"lints": {"workspace": inherits}}
    metadata: Package = {
        "name": package,
        "publish": [] if not publish else None,
        "dependencies": dependencies,
    }
    return list(check_package(metadata, manifest))


class Boundaries(unittest.TestCase):
    def test_the_model_cannot_import_the_engine_under_an_alias(self) -> None:
        found = check("model", dependency("engine", rename="render"))
        self.assertTrue(any("engine" in issue and "model" in issue for issue in found))

    def test_platform_and_optional_dependencies_count_even_on_another_machine(self) -> None:
        edge = dependency("cpal", target='cfg(target_os = "windows")', optional=True)
        self.assertTrue(check("studio", edge))
        self.assertFalse(check("host", edge))

    def test_a_build_script_is_part_of_the_build(self) -> None:
        self.assertTrue(check("project", dependency("desktop", kind="build")))
        self.assertTrue(check("timing", dependency("model", kind="build")))

    def test_the_host_can_drive_a_song_in_an_example_only(self) -> None:
        self.assertEqual(check("host", dependency("headless", kind="dev")), [])
        self.assertTrue(check("host", dependency("headless")))

    def test_our_host_and_its_isolated_plugin_worker_stay_apart(self) -> None:
        self.assertEqual(check("plugin-worker", dependency("vst3")), [])
        self.assertTrue(check("rack", dependency("vst3")))
        self.assertTrue(check("headless", dependency("plugins")))
        self.assertTrue(check("studio", dependency("rack")))
        self.assertTrue(check("engine", dependency("project")))

    def test_only_the_window_uses_rune(self) -> None:
        self.assertFalse(check("desktop", dependency("rune")))
        self.assertTrue(check("studio", dependency("rune")))
        self.assertTrue(check("headless", dependency("rune", kind="dev")))

    def test_the_kernel_keeps_its_small_set_of_libraries(self) -> None:
        self.assertFalse(check("tape", dependency("rtrb"), dependency("sound")))
        self.assertTrue(check("tape", dependency("tokio")))
        self.assertTrue(check("engine", dependency("cpal")))
        self.assertTrue(check("touch", dependency("json")))
        self.assertEqual(check("engine", dependency("serde_json", kind="dev")), [])

    def test_a_new_crate_must_pick_a_place_and_keep_the_lints(self) -> None:
        self.assertTrue(check("unclassified"))
        self.assertTrue(check("sound", inherits=False))
        self.assertTrue(check("sound", publish=True))
        self.assertEqual(check("sound"), [])


if __name__ == "__main__":
    unittest.main()
