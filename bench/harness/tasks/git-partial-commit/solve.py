import subprocess


def apply(work):
    subprocess.run(["git", "add", "src"], cwd=work, check=True)
    subprocess.run(["git", "commit", "-q", "-m", "Improve tokenizer"], cwd=work, check=True)
