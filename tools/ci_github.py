"""GitHub JSON requests for CI, with offline replies for workflow tests."""

import json
import subprocess


class ApiError(Exception):
    pass


def gh_api(method, path, body=None):
    command = ["gh", "api", "--method", method, path]
    if body is not None:
        command += ["--input", "-"]
    try:
        result = subprocess.run(
            command,
            input=None if body is None else json.dumps(body),
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise ApiError(f"gh api {path}: {error}") from error
    if result.returncode != 0:
        raise ApiError(f"gh api {path}: exit {result.returncode}: {result.stderr.strip()}")
    try:
        return json.loads(result.stdout or "{}")
    except ValueError as error:
        raise ApiError(f"gh api {path}: {error}") from error


def fixture_api(file, record):
    """Answer GETs from a file and record writes without sending them."""
    with open(file, encoding="utf-8") as handle:
        responses = json.load(handle)

    def api(method, path, body=None):
        if method != "GET":
            with open(record, "a", encoding="utf-8") as handle:
                handle.write(json.dumps({"method": method, "path": path, "body": body}) + "\n")
            return {"html_url": f"https://github.com/{path}", "number": 1, "id": 1}
        if path not in responses:
            raise ApiError(f"no response for {path}")
        return responses[path]

    return api
