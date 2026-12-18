import unittest

import accounts
import contacts
import newsletter


class EmailUsersTest(unittest.TestCase):
    def test_accounts(self):
        self.assertEqual(accounts.create_account(" Ada@Example.org ", "longenough")["email"], "ada@example.org")
        with self.assertRaises(accounts.SignupError):
            accounts.create_account("not-an-email", "longenough")

    def test_newsletter(self):
        self.assertEqual(
            newsletter.subscribe(["a@b.io", "A@B.io", "nope", "c@d.co.uk"]),
            (["a@b.io", "c@d.co.uk"], ["nope"]),
        )

    def test_contacts(self):
        self.assertTrue(contacts.contact_card("Ada", "ada@example.org")["reachable"])
        self.assertIsNone(contacts.contact_card("X", "x@localhost")["email"])


if __name__ == "__main__":
    unittest.main()
