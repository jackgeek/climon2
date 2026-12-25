// Where the web monitor's own worker is: the notification worker, at one
// fixed scope that holds no page and with one fixed script (resolution
// #1014, items 23 to 25). Both are below the page's address.

/** The scope of the web monitor's own worker. */
export const OWN_SCOPE = "/notify/";

/** The script of the web monitor's own worker. */
export const OWN_SCRIPT = "/notify/worker.js";
