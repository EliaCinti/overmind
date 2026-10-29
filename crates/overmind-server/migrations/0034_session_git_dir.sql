-- The worktree's real git directory, read when the server created it and
-- before the agent ran (plan 2026-10-29). The `.git` file in the run dir is
-- the agent's to rewrite; every git call the server makes there afterwards
-- names this directory instead of asking the worktree where it is.
ALTER TABLE agent_task_sessions ADD COLUMN git_dir TEXT;
