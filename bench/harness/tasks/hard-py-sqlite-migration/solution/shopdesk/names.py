"""Customer names as people see them, and how a name is split (docs/customer-names.md)."""


def normalize(text):
    """`text` with every run of whitespace turned into one space and no space at either end."""
    return " ".join((text or "").split())


def split_name(name):
    """(given_name, family_name) of a name as entered.

        split_name("Anna Schmidt") == ("Anna", "Schmidt")
        split_name("van der Berg, Anna Maria") == ("Anna Maria", "van der Berg")
        split_name("Madonna") == ("Madonna", "")
    """
    text = normalize(name)
    if "," in text:
        family, _, given = text.partition(",")
        return given.strip(), family.strip()
    words = text.split(" ") if text else []
    if not words:
        return "", ""
    if len(words) == 1:
        return words[0], ""
    return " ".join(words[:-1]), words[-1]


def display_name(given_name, family_name):
    """The name as shown in lists, reports and the export: the given name, then the family name."""
    return " ".join(part for part in (given_name or "", family_name or "") if part)
