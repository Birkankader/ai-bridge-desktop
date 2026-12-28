"""The folder a job works in. Nothing in it is needed once the job is done."""

import pathlib
import shutil


def folder(root, job_id):
    path = pathlib.Path(root) / str(int(job_id))
    path.mkdir(parents=True, exist_ok=True)
    return path


def remove(path):
    """Removes a job's folder. What cannot be removed now stays: the nightly cleanup takes it, and a
    job that is done must not fail over its scratch files."""
    shutil.rmtree(path, ignore_errors=True)
