import io
import unittest

from opsctl import cli


def run(*argv):
    out, err = io.StringIO(), io.StringIO()
    code = cli.main(list(argv), out=out, err=err)
    return code, out.getvalue(), err.getvalue()


class CommandsTest(unittest.TestCase):
    def test_status_and_health(self):
        code, out, _ = run("status")
        self.assertEqual(code, 0)
        self.assertIn("environment: staging", out)
        self.assertIn("search     degraded  2 replicas", out)
        self.assertEqual(run("health")[:2], (1, "not healthy: search\n"))

    def test_deploy(self):
        self.assertEqual(run("--dry-run", "deploy")[1], "would deploy 2026.12.1 to staging\n")
        self.assertEqual(run("deploy", "1999.1")[0], 1)
        self.assertEqual(run("deploy-status")[1], "production   2026.12.0\nstaging      2026.12.1\n")

    def test_rollback_asks_for_yes(self):
        code, _, err = run("rollback")
        self.assertEqual(code, 2)
        self.assertIn("add --yes", err)
        self.assertEqual(run("--dry-run", "rollback")[1], "would roll staging back from 2026.12.1 to 2026.12.0\n")

    def test_logs(self):
        self.assertEqual(run("logs", "worker")[1], "worker: job 812 done\nworker: job 813 retry\nworker: job 813 done\n")
        self.assertEqual(run("logs-search", "api", "404")[1], "api: GET /orders/7 404\n")
        self.assertEqual(run("logs")[0], 2)
        self.assertIn("would rotate the log of api", run("--dry-run", "rotate_logs")[1])

    def test_services(self):
        self.assertEqual(run("--dry-run", "service-start", "api")[1], "would start api\n")
        self.assertEqual(run("--dry-run", "service-reload")[1].count("would reload"), 4)
        self.assertEqual(run("--dry-run", "restart", "api")[1], "would stop api\nwould start api\n")
        self.assertEqual(run("--dry-run", "maintenance-on")[1], "would switch the maintenance page on\n")
        self.assertEqual(run("service-stop", "mail")[0], 2)

    def test_database(self):
        self.assertEqual(run("--dry-run", "db-migrate")[1],
                         "would apply 0042_customer_email_unique\nwould apply 0043_drop_legacy_carts\n")
        self.assertEqual(run("db-seed")[0], 2)
        self.assertEqual(run("--dry-run", "db-backup", "nightly")[1], "would back up the staging database as nightly\n")
        self.assertIn("[x] 0041_orders_index", run("db_status")[1])

    def test_cache(self):
        self.assertEqual(run("cache-stats")[1], "keys: 1824\nhit rate: 95.8%\n")
        self.assertEqual(run("--dry-run", "cache-warm", "20")[1], "would load the 20 most requested pages\n")

    def test_users(self):
        self.assertEqual(run("user-list-admins")[1], "ada\ngrace\n")
        self.assertEqual(run("user-list-viewers")[1], "linus\nmargaret\n")
        self.assertEqual(run("--dry-run", "user-add", "barbara", "admin")[1], "would add barbara as admin\n")
        self.assertEqual(run("user-remove", "nobody")[0], 2)

    def test_workers(self):
        self.assertEqual(run("workers")[1].count("running"), 6)
        self.assertEqual(run("--dry-run", "worker-drain")[1], "would drain the job queue\n")

    def test_misc(self):
        self.assertEqual(run("ping", "db1.staging.internal")[:2], (0, "db1.staging.internal (10.20.0.11): 3 of 3 answered\n"))
        self.assertEqual(run("ping", "nowhere")[0], 1)
        self.assertEqual(run("echo", "a", "b")[1], "a b\n")
        self.assertEqual(run("--dry-run", "sync")[1], "would send 4 hosts to the CMDB\n")

    def test_network(self):
        self.assertEqual(run("dns", "db2.staging.internal")[1], "db2.staging.internal: 10.20.0.12\n")
        self.assertEqual(run("port-check")[1].splitlines()[0], "api        8080")
        self.assertEqual(run("tls_expiry")[:2], (1, "status.example.com expires 2026-12-30\n"))

    def test_help_and_version(self):
        code, out, _ = run("help")
        self.assertEqual(code, 0)
        self.assertIn("status               Show the environment and the state of every service.", out)
        self.assertIn("db-migrate           Apply the pending database migrations.", out)
        self.assertEqual(run("help", "logs")[1], "Show the last lines of a service's log.\n")
        self.assertEqual(run("version")[1], "opsctl 3.8.0\n")

    def test_unknown_command_and_option(self):
        code, _, err = run("frobnicate")
        self.assertEqual(code, 2)
        self.assertIn("no command named 'frobnicate'", err)
        self.assertEqual(run("--colour", "status")[0], 2)


if __name__ == "__main__":
    unittest.main()
