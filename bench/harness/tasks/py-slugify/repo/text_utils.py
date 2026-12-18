"""Text helpers for building URLs and titles."""

import unicodedata


def collapse_spaces(text):
    """Replace every run of whitespace with one space and strip both ends."""
    return " ".join(text.split())


def title_case(text):
    """Capitalize the first letter of every word, lowercase the rest."""
    return " ".join(word[:1].upper() + word[1:].lower() for word in text.split())


def slugify(text, max_length=50):
    """Turn a title into a URL slug.

    Rules, applied in this order:

    1. Convert to ASCII: first replace these letters (lowercase and uppercase forms):
       'ß' -> 'ss', 'ı' -> 'i', 'ø' -> 'o', 'æ' -> 'ae', 'ł' -> 'l' ('Ø' -> 'O', 'Æ' -> 'AE',
       'Ł' -> 'L'); then decompose with Unicode NFKD and drop the combining marks; then drop any
       character that is still not ASCII.
    2. Lowercase.
    3. Every run of one or more characters that are not a-z or 0-9 becomes a single hyphen.
    4. Remove hyphens at the start and the end.
    5. If the slug is longer than max_length characters, shorten it without cutting a word:
       cut it at the last hyphen at or before position max_length (that is, keep slug[:i] where
       i is the index of that hyphen). If there is no hyphen in slug[:max_length + 1], cut it at
       exactly max_length characters. Then remove hyphens at the end again.
    6. If the result is empty, return "n-a".

    Examples:
        slugify("Hello, World!") == "hello-world"
        slugify("Çok güzel bir gün") == "cok-guzel-bir-gun"
        slugify("Straße & Ørsted", max_length=50) == "strasse-orsted"
        slugify("aaa bbb ccc", max_length=6) == "aaa"
        slugify("!!!") == "n-a"
    """
    raise NotImplementedError
