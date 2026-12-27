// The keyboard lives outside the product frame. Resizing that frame leaves
// the product in charge of fitting the terminal and handling input.
export function previewKeyboard() {
  const board = parent.document.getElementById("keyboard")!;
  const toggle = document.getElementById("strip-keyboard")!;
  const field = () => document.querySelector<HTMLTextAreaElement>(".xterm-helper-textarea");
  const nativeMode = field()?.getAttribute("inputmode");
  let shifted = false;
  let symbols = false;
  const hide = () => {
    board.hidden = true;
    toggle.setAttribute("aria-expanded", "false");
    if (nativeMode) field()?.setAttribute("inputmode", nativeMode);
    else field()?.removeAttribute("inputmode");
  };

  function type(key: string) {
    const input = field();
    if (!input || board.hidden) return;
    input.inputMode = "none";
    input.focus({preventScroll:true});
    const init = { bubbles:true, cancelable:true };
    if (key === "Enter" || key === "Backspace") {
      const keyCode = key === "Enter" ? 13 : 8;
      for (const event of ["keydown", "keyup"])
        input.dispatchEvent(new KeyboardEvent(event, {...init, key, code:key, keyCode, which:keyCode}));
    } else {
      const edit = {...init, inputType:"insertText", data:key};
      if (input.dispatchEvent(new InputEvent("beforeinput", edit))) {
        input.setRangeText(key, input.selectionStart, input.selectionEnd, "end");
        input.dispatchEvent(new InputEvent("input", {...edit, cancelable:false}));
      }
    }
    if (shifted) { shifted = false; draw(); }
  }

  function draw() {
    board.replaceChildren();
    const rows = symbols ? ["1234567890", "-/:;()$&@", ".,?!'\"\\"] : ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
    const addRow = () => board.appendChild(parent.document.createElement("div"));
    function button(row: HTMLElement, label: string, press: () => void, style = "action") {
      const key = row.appendChild(parent.document.createElement("button"));
      key.type = "button";
      key.textContent = label;
      key.className = style;
      key.onclick = press;
      return key;
    }
    rows.forEach((letters, index) => {
      const row = addRow();
      if (index === 2 && !symbols) {
        const shift = button(row, "⇧", () => { shifted = !shifted; draw(); });
        shift.setAttribute("aria-label","Shift");
        shift.setAttribute("aria-pressed",String(shifted));
      }
      for (const letter of shifted ? letters.toUpperCase() : letters)
        button(row, letter, () => type(letter), "");
      if (index === 2)
        button(row, "⌫", () => type("Backspace")).setAttribute("aria-label","Backspace");
    });
    const bottom = addRow();
    button(bottom, symbols ? "ABC" : "123", () => { symbols = !symbols; shifted = false; draw(); });
    button(bottom, "space", () => type(" "), "action space");
    button(bottom, "Enter", () => type("Enter"), "action enter");
    button(bottom, "⌄", () => { hide(); toggle.focus(); }).setAttribute("aria-label","Hide keyboard");
  }

  board.addEventListener("mousedown", event => event.preventDefault());
  toggle.addEventListener("click", event => {
    if (!board.hidden) {
      event.stopImmediatePropagation();
      hide();
      toggle.focus();
      return;
    }
    const input = field();
    if (!input) return;
    input.inputMode = "none";
    shifted = symbols = false;
    draw();
    board.hidden = false;
    toggle.setAttribute("aria-expanded","true");
    board.scrollIntoView({block:"nearest"});
  }, true);
  document.addEventListener("pointerdown", event => {
    if (board.hidden || !(event.target instanceof Element)) return;
    if (event.target.closest("#strip-keyboard, #key-row")) return;
    if (event.target.closest("#terminal")) field()?.blur();
    hide();
  }, true);
  return hide;
}
