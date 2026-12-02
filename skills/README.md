# AI skills for floorlight

Three [Claude Code skills](https://docs.claude.com/en/docs/claude-code/skills) that give an
AI assistant what it needs to help with floorlight. Each folder has a `SKILL.md` (when to
use it, how to work) and reference files for depth.

| Skill | For | What it does |
|---|---|---|
| [`floorlight-help`](floorlight-help/SKILL.md) | users | Answers questions and guides setup: HA add-on, standalone hub, kiosk; pairing browsers, phones and apps; roles; the HA connection; houses and the editor; binding entities; media pill, quick access, alerts, themes, quality, backups, remote access; troubleshooting. Quotes the exact UI labels. |
| [`floorlight-floorplan`](floorlight-floorplan/SKILL.md) | users | Turns a floor-plan image or photo into a floorlight house file (`.ron`) with walls, doors, windows, rooms and furniture, then delivers it as a file to import or uploads it with the hub's house API ([docs/guide/house-api.md](../docs/guide/house-api.md)). |
| [`floorlight-developer`](floorlight-developer/SKILL.md) | contributors and forks | Architecture, crate map, the engineering rules (sans-io + wasm, replica-only UI, render on demand, no per-frame allocation, design system, Fluent i18n, protocol versioning), tests, checks, benches and budgets, releases, recipes for common changes, and how a fork renames its images and repos. |

## Install

**Claude Code, for all your projects:** copy a skill folder into `~/.claude/skills/`:

```sh
mkdir -p ~/.claude/skills
cp -r skills/floorlight-help skills/floorlight-floorplan ~/.claude/skills/
```

**Claude Code, for one project:** copy it into that project's `.claude/skills/` instead.
Inside a clone of this repository, for example:

```sh
mkdir -p .claude/skills
cp -r skills/floorlight-developer .claude/skills/
```

Claude Code picks skills up by their `description` and loads them when a request matches;
you can also ask for one by name ("use the floorlight-floorplan skill").

**Other AI tools:** the files are plain Markdown. Give the tool the `SKILL.md` and the
reference files of a skill as instructions or context (for example as project knowledge or
a custom-instructions file). The YAML header at the top can stay; it only names the skill
and says when to use it.

## Notes

- The skills describe floorlight 1.0. They point to files in this repository (`docs/guide/`,
  `crates/…`) as the source of truth; when the two disagree, the repository wins.
- Never paste HA tokens, device tokens or pairing codes into a chat with an AI. The
  floorplan skill asks the user to run the API commands themselves.
