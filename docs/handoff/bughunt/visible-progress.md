16:09:01 visible pass started (ib-vis)
16:11:04 run1 tabs probe (TS-1/3/4/2) starting
16:11:49 run1 done: TS-1 zoom confirmed (928x626 -> 1512x896 zoomed=true), menu rename editor gone at next check
16:11:53 run2 tab hit-grid/click/drag
16:12:22 run2 done: title NSTextField (82..474pt x 8..24pt) over tab labels swallows tab0 click; begin_tab_rename editor gone within 1.5s
16:12:26 run3 control clicks in WinitView strip
16:12:44 run3 done: control click at y=5pt selects tab0 (synthetic input reaches winit); dblclick tab1 label zooms; drag: no reorder, no move
16:12:56 run4 bench-cat visible + idle 20s visible
16:13:42 run4 done: bench-cat visible frames 2916/25.3s pace now55 ticked2888 waits5958 ticks2912 maxgap138ms; idle 21s frames138 ticks138
16:13:46 run5 minimise during output
16:14:19 run5 done: minimised 3s while output arrived, frames frozen at 33, after deminiaturize frames 116, shot mini-after.png shows MARKER-END -> NOT REPRODUCED
16:14:22 run6 SK-3 zoom focus
16:15:04 run6 done: SK-3 CONFIRMED on screen (sk3-after-typing.png shows zoomed left pane, xxx went to hidden right pane, sk3-unzoomed.png)
16:15:11 run7 MR-3 modal alert
16:15:48 run7 done: during 8s modal alert CPU ~83% (top), idle wakeups flat, pace counts frozen
16:15:48 run8 MR-3 sample stack during modal
16:16:30 run8 done: sample during modal = main thread in __CFRunLoopRun/__CFRunLoopDoBlocks spin (no idle sleep)
16:16:30 run9 modal control with --no-flicker --reduce-motion
16:17:02 run9 done: VS-2 modal CPU ~84% reproduced with --no-flicker --reduce-motion
16:17:17 run10/11 MR-4 autoscroll stream vs idle
16:18:15 run10-13 done: MR-4 autoscroll ~20 steps/s with stream (frames ~118/s) and idle, also with 1s probe clamp -> NOT REPRODUCED
16:18:27 run14 SK-5 context menu
16:18:41 run14 done: SK-5 right-click+Esc then click in other pane focused it, capture None -> NOT REPRODUCED (menu open not proven)
16:18:41 VISIBLE DONE owner free
