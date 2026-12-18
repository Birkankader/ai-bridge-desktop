"""Customer names as people see them."""


def normalize(text):
    """`text` with every run of whitespace turned into one space and no space at either end."""
    return " ".join((text or "").split())


def display_name(full_name):
    """The name as shown in lists, reports and the export: given names first, then the family name.

    Records imported from the previous system are in the form "Family, Given" and are shown
    as "Given Family". Whitespace is collapsed.

        display_name("  Anna   Schmidt ") == "Anna Schmidt"
        display_name("Schmidt, Anna") == "Anna Schmidt"
    """
    text = normalize(full_name)
    family, comma, given = text.partition(",")
    if comma:
        text = f"{given.strip()} {family.strip()}".strip()
    return text
