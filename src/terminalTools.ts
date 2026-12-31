import { listen, TauriEvent } from "@tauri-apps/api/event";
import { SearchAddon } from "@xterm/addon-search";
import type { Terminal } from "@xterm/xterm";

export function terminalTools(node: HTMLDivElement, term: Terminal) {
  const search = new SearchAddon();
  term.loadAddon(search);
  const form = document.createElement("form");
  form.className = "termFind";
  form.hidden = true;
  form.innerHTML =
    '<input aria-label="Find in terminal" type="search" placeholder="Find in terminal"><output></output><button type="button" title="Previous">↑</button><button title="Next">↓</button><button type="button" title="Close">×</button>';
  node.append(form);
  const field = form.querySelector("input")!;
  const buttons = form.querySelectorAll("button");
  function find(back = false, incremental = false) {
    const options = { incremental };
    const found = back
      ? search.findPrevious(field.value, options)
      : search.findNext(field.value, options);
    form.querySelector("output")!.value =
      found || !field.value ? "" : "Not found";
  }
  function close() {
    form.hidden = true;
    term.clearSelection();
    term.focus();
  }
  field.oninput = () => find(false, true);
  field.onkeydown = (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
    if (e.key === "Enter") {
      e.preventDefault();
      find(e.shiftKey);
    }
  };
  buttons[0].onclick = () => find(true);
  form.onsubmit = (e) => {
    e.preventDefault();
    find();
  };
  buttons[2].onclick = close;
  function key(e: KeyboardEvent) {
    if (e.ctrlKey && e.shiftKey && e.code === "KeyF") {
      e.preventDefault();
      form.hidden = false;
      field.focus();
      field.select();
    }
  }
  node.addEventListener("keydown", key, true);
  const drop = listen<{ paths: string[]; position: { x: number; y: number } }>(
    TauriEvent.DRAG_DROP,
    ({ payload: { paths, position } }) => {
      const target = document.elementFromPoint(
        position.x / devicePixelRatio,
        position.y / devicePixelRatio,
      );
      if (
        !node.contains(target) ||
        !form.hidden ||
        paths.some((p) => /[\x00-\x1f\x7f]/.test(p))
      )
        return;
      term.focus();
      term.paste(
        paths
          .map((path) => "'" + path.replaceAll("'", "'\\''") + "'")
          .join(" ") + " ",
      );
    },
  );
  return () => {
    node.removeEventListener("keydown", key, true);
    form.remove();
    void drop.then((stop) => stop());
  };
}
