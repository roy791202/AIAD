Feature: Approval-gated GitWritePort.reflog_expire
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-REFLOG-EXPIRE-01-1
  Scenario: Denied approval does not expire reflogs
    Given a repository whose HEAD reflog has more than one entry
    When reflog_expire is called with GitWriteApproval denied
    Then the call fails as permission denied
    And git reflog still lists those entries

  @PD-GIT-REFLOG-EXPIRE-01-2
  Scenario: Approved reflog_expire uses a conservative expire window
    Given a local repository with a HEAD reflog
    When reflog_expire is called with granted approval
    Then git reflog expire --expire=90.days.ago --expire-unreachable=90.days.ago --all -- runs
    And recent HEAD reflog entries remain
    And no --expire=now, --expire=all, expire=now, prune --expire=now, reset --hard, fetch, or push runs

  @PD-GIT-REFLOG-EXPIRE-01-3
  Scenario: Missing repos and option-like paths fail honestly
    Given no valid git repository at the given path
    When reflog_expire is called with an empty path, --expire=now, or option-like repo paths
    Then the call fails without rewriting reflogs
    And reachable commits stay reachable
