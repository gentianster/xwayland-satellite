/* X11 placement probe: maps one toplevel (solid magenta, so a screenshot can
 * find it) with a chosen geometry and WM hints, waits, then prints where it
 * actually ended up and its _NET_WM_STATE.
 *
 * build: cc -O2 -o x11-placement-probe tools/x11-placement-probe.c -lX11
 * usage: x11-placement-probe WxH+X+Y [--min WxH] [--inc WxH] [--undecorated]
 *                            [--wait SECONDS] [--title T]
 * The geometry is set as USPosition/USSize (like Resolve / Qt restoreGeometry)
 * with StaticGravity when --min is given. Output (one line, key=value):
 *   requested=WxH+X+Y actual=WxH+X+Y state=ATOM,ATOM
 */
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void print_state(Display *d, Window w) {
    Atom net_wm_state = XInternAtom(d, "_NET_WM_STATE", False);
    Atom type;
    int format;
    unsigned long n, after;
    unsigned char *data = NULL;
    printf(" state=");
    if (XGetWindowProperty(d, w, net_wm_state, 0, 64, False, XA_ATOM, &type, &format, &n,
                           &after, &data) == Success && data) {
        Atom *atoms = (Atom *)data;
        for (unsigned long i = 0; i < n; i++) {
            char *name = XGetAtomName(d, atoms[i]);
            printf("%s%s", i ? "," : "", name + (strncmp(name, "_NET_WM_STATE_", 14) ? 0 : 14));
            XFree(name);
        }
        XFree(data);
    }
    if (!data || n == 0) printf("none");
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s WxH+X+Y [--min WxH] [--inc WxH] [--undecorated] [--wait S] [--title T]\n", argv[0]);
        return 2;
    }
    int x = 0, y = 0;
    unsigned int w = 1, h = 1;
    int mask = XParseGeometry(argv[1], &x, &y, &w, &h);
    if (!(mask & WidthValue) || !(mask & HeightValue)) {
        fprintf(stderr, "bad geometry %s\n", argv[1]);
        return 2;
    }
    unsigned int minw = 0, minh = 0, incw = 0, inch = 0;
    int undecorated = 0;
    double wait = 3.0;
    const char *title = "x11-placement-probe";
    for (int i = 2; i < argc; i++) {
        if (!strcmp(argv[i], "--min") && i + 1 < argc) sscanf(argv[++i], "%ux%u", &minw, &minh);
        else if (!strcmp(argv[i], "--inc") && i + 1 < argc) sscanf(argv[++i], "%ux%u", &incw, &inch);
        else if (!strcmp(argv[i], "--undecorated")) undecorated = 1;
        else if (!strcmp(argv[i], "--wait") && i + 1 < argc) wait = atof(argv[++i]);
        else if (!strcmp(argv[i], "--title") && i + 1 < argc) title = argv[++i];
        else { fprintf(stderr, "unknown argument %s\n", argv[i]); return 2; }
    }

    Display *d = XOpenDisplay(NULL);
    if (!d) { fprintf(stderr, "cannot open display\n"); return 2; }
    Window root = DefaultRootWindow(d);
    Window win = XCreateSimpleWindow(d, root, x, y, w, h, 0, 0, 0xff00ff);
    XStoreName(d, win, title);
    XClassHint class = {(char *)"x11-placement-probe", (char *)"X11PlacementProbe"};
    XSetClassHint(d, win, &class);

    XSizeHints *hints = XAllocSizeHints();
    hints->flags = USPosition | USSize;
    hints->x = x; hints->y = y; hints->width = w; hints->height = h;
    if (minw && minh) {
        hints->flags |= PMinSize | PWinGravity;
        hints->min_width = minw; hints->min_height = minh;
        hints->win_gravity = StaticGravity;
    }
    if (incw && inch) {
        hints->flags |= PResizeInc;
        hints->width_inc = incw; hints->height_inc = inch;
    }
    XSetWMNormalHints(d, win, hints);
    XFree(hints);

    if (undecorated) {
        /* flags=MWM_HINTS_DECORATIONS, functions=1 (ignored), decorations=0 */
        long motif[5] = {2, 1, 0, 0, 0};
        Atom a = XInternAtom(d, "_MOTIF_WM_HINTS", False);
        XChangeProperty(d, win, a, a, 32, PropModeReplace, (unsigned char *)motif, 5);
    }

    XMapWindow(d, win);
    XFlush(d);
    usleep((useconds_t)(wait * 1e6));
    XSync(d, False);

    XWindowAttributes attr;
    XGetWindowAttributes(d, win, &attr);
    int ax = 0, ay = 0;
    Window child;
    XTranslateCoordinates(d, win, root, 0, 0, &ax, &ay, &child);
    printf("requested=%ux%u%+d%+d actual=%dx%d%+d%+d", w, h, x, y, attr.width, attr.height, ax, ay);
    print_state(d, win);
    printf("\n");
    fflush(stdout);
    XCloseDisplay(d);
    return 0;
}
