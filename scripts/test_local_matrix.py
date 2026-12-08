import tempfile
import unittest
import subprocess

from local_matrix import compose_command, loopback_endpoint, run_profile, tool_command
from node_probe import ProbeError


class MatrixTests(unittest.TestCase):
    def test_tool_invocation_cannot_build_or_start_dependencies(self):
        command = tool_command(compose_command("pos", "trace-check-pos-test"), "fixtures")
        self.assertIn("--no-build", command)
        self.assertIn("--no-deps", command)
        self.assertEqual(command[command.index("--pull") + 1], "never")
        self.assertNotIn("--build", command)

    def test_refuses_non_loopback_or_multiple_bindings(self):
        self.assertEqual(loopback_endpoint("127.0.0.1:49152"), "http://127.0.0.1:49152")
        for value in ["0.0.0.0:80", "127.0.0.1:0", "127.0.0.1:80\n127.0.0.1:81"]:
            with self.assertRaises(ProbeError):
                loopback_endpoint(value)

    def test_name_collision_is_never_cleaned(self):
        commands = []
        def runner(command, **kwargs):
            commands.append(command)
            return "existing-resource"
        with tempfile.TemporaryDirectory() as output:
            with self.assertRaises(ProbeError):
                run_profile("ganache", "itest", runner=runner, output_root=output)
        self.assertEqual(len(commands), 1)
        self.assertFalse(any("down" in command for command in commands))

    def test_failed_start_only_cleans_newly_owned_project(self):
        commands = []
        def runner(command, **kwargs):
            commands.append(command)
            if "up" in command:
                raise subprocess.CalledProcessError(1, command)
            return ""
        with tempfile.TemporaryDirectory() as output:
            with self.assertRaises(subprocess.CalledProcessError):
                run_profile("pos", "itest", runner=runner, output_root=output)
        up = next(command for command in commands if "up" in command)
        down = next(command for command in commands if "down" in command)
        self.assertEqual(up[up.index("-p") + 1], down[down.index("-p") + 1])
        self.assertTrue(down[down.index("-p") + 1].startswith("trace-check-pos-"))
        self.assertIn("--no-build", up)

    def test_missing_images_do_not_create_or_clean_stacks(self):
        commands = []
        def runner(command, **kwargs):
            commands.append(command)
            if "inspect" in command:
                raise subprocess.CalledProcessError(1, command)
            return ""
        with tempfile.TemporaryDirectory() as output:
            with self.assertRaises(subprocess.CalledProcessError):
                run_profile("ganache", "e2e", runner=runner, output_root=output)
        self.assertFalse(any("up" in command or "down" in command for command in commands))


if __name__ == "__main__":
    unittest.main()
