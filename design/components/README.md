# Component gallery

The [design system](../system/README.md) contains the interactive gallery, 24 proposed component contracts and the workbench screen index. Build the guide and open **Components** to switch surface and density. [system.json](../system/system.json) is the searchable export.

| Role | Web reference | Studio starting point |
| --- | --- | --- |
| Workspace and inspector | Workbench v1.3 Overview and Engine | `shell::frame` |
| Reading surface | Light press, Book | `paper::page`, `paper::hero`, `paper::section_title` |
| Action | `ui/button-primary.svg`, `ui/button-outline.svg` on paper. Square fill and bone text on ink | `shell::icon_action`, `shell::icon_action_gated` for icon actions |
| Name | Persistent label on paper or ink | `shell::name_field` |
| Status and focus | [Semantic pairs](../tokens.yaml) | Inspect native colours in `studio/src/shell.rs` and verify the rendered pair |

These paths identify where to inspect existing code. Track a shared implementation here with both surfaces, interaction states, real consumer path and test. Keep proposed examples distinct from shipped components.
