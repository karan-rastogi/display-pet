# Instructions for Command Code

## Constraints
- Do NOT push to `main`. Always create a branch named `agent/ticket-XXX` and open a Pull Request.
- Do NOT modify: `src-tauri/capabilities/*.json`, `tauri.conf.json` (security section), `.github/workflows/`, `backend/src/main/resources/application*.yml`.
- Do NOT hardcode any secrets, API keys, tokens, or passwords.
- Do NOT use wildcard permissions in Tauri capabilities. Deny-by-default only.
- If a task requires changing a file in the forbidden list, STOP and report back.

## Workflow
1. Create branch `agent/ticket-XXX` from `main`.
2. Implement the ticket.
3. Run tests locally if possible.
4. Commit and push to the branch.
5. Open a Pull Request against `main`.
