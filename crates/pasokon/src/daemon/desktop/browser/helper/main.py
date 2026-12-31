import json
import sys


def send(answer):
    try:
        text = json.dumps(answer, ensure_ascii=True, separators=(",", ":"))
        sys.stdout.write(text)
        sys.stdout.flush()
    except Exception:
        pass


def main():
    try:
        request = json.loads(sys.stdin.buffer.read().decode("utf-8"))
        if not isinstance(request, dict):
            send({"ok": False, "error": "bad_request"})
            return
        tool = request.get("tool")
        if tool == "open":
            answer = open_page(request)
        elif tool == "state":
            answer = state_page(request)
        elif tool == "click":
            answer = click_page(request)
        elif tool == "type":
            answer = type_page(request)
        elif tool == "eval":
            answer = eval_page(request)
        else:
            answer = {"ok": False, "error": "bad_request"}
        send(answer)
    except Exception:
        send({"ok": False, "error": "backend"})


main()
