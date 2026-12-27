// Draws which parts of the page show around the session, and the sidebar's
// width and what it is: expanded, or collapsed to its circles. What shows is
// decided in layout.ts, and what each part holds is its own file's.
import { measures } from "./edge";
import { type Layout, SIDEBAR_LEAST, widest } from "./layout";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** Draws the parts of `layout`. The sidebar has its list once the sessions are `listed`. */
export function draw(layout: Layout, listed: boolean): void {
  const { shown, sidebar } = layout;
  const collapsed = sidebar === "collapsed";
    element("sidebar").hidden = !shown.sidebar;
    element("sessions").hidden = !listed;
    element("sessions").classList.toggle("compact", !collapsed);
    element("sidebar").classList.toggle("collapsed", collapsed);
    const width = layout.width(innerWidth);
    element("sidebar").style.width = collapsed ? "53px" : `${width}px`;
    measures(element("edge"), SIDEBAR_LEAST, width, widest(innerWidth));
    const swap = collapsed ? "Expand sessions" : "Collapse sessions";
    element("collapse").title = swap;
    element("collapse").setAttribute("aria-label", swap);
    element("header").hidden = !shown.header;
    element("show-sessions").hidden = sidebar !== "closed";
    element("show-drawers").hidden = !shown.wayBack;
    element("strip").hidden = !shown.strip;
    // A device with a mouse or a keyboard needs neither the one button for
    // all of the sheet beside the toolbar's, nor one for its own keyboard.
    element("header-sessions").hidden = !shown.keyRow;
    element("strip-keyboard").hidden = !shown.keyRow;
    element("touch-keyboard").hidden = !shown.keyRow;
}
