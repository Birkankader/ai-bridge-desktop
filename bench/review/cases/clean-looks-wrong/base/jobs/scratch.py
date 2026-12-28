"""The folder a job works in. Nothing in it is needed once the job is done."""

import os
import pathlib


def folder(root, job_id):
    path = pathlib.Path(root) / str(int(job_id))
    path.mkdir(parents=True, exist_ok=True)
    return path


def remove(path):
    for name in os.listdir(path):
        os.remove(os.path.join(path, name))
    os.rmdir(path)
