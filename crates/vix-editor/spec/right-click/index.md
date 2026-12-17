# Right click

Right click on text displays a context menu with menuitems that are clipboard verbs:

| Label | Action |
|-|-|
| Cut | cut |
| Copy | copy |
| Paste | paste |
| *separator* ||
| Select All | select_all |
| Select More | select_more (use the selection otherwise select the word)
| Select Less | select_less (use the selection otherwise noop)
| *separator* |
| Find... | find with the selection |
| Find Next | find_next (use the selection otherwise use the word)
| Find Previous | find_previous (use the selection otherwise use the word)

## Menus from their surface (T1033)

The context menu shows the rows its surface gave it when it opened
(`App::open_menu_with`, `tui/src/app/context_menu.rs::ContextEntry`):
the table above for text, and a grid's own items for a grid (the Table
Editor, Column View and the database results grid; see
[`vix-data-grid`](../../../vix-data-grid/spec/index.md#the-context-menu-t1033)).
Each row is a label key and an action id, and may carry a reason: such a
row is drawn dimmed with its reason after the label, and choosing it shows
the reason in the status line and runs nothing. Separators are rules that
the arrow keys and the mouse skip. The menu draws above every grid.
