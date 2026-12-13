Feature: Approval-gated GitWritePort.clone_repo
  Background:
    Given GitWritePort adapters

  @PD-GIT-CLONE-01-1
  Scenario: Denied approval does not clone
    Given a reachable local source and an empty dest
    When GitWritePort.clone_repo is called with GitWriteApproval denied
    Then the call fails as permission denied
    And dest has no .git and no cloned files

  @PD-GIT-CLONE-01-2
  Scenario: Approved clone of a reachable local source into empty dest
    Given a reachable local source and an empty dest
    When GitWritePort.clone_repo is called with granted approval
    Then dest is a non-bare clone with HEAD attached
    And the command is git clone --progress -- <url> <dest>
    And the clone is never --bare, --mirror, --recurse-submodules, or force

  @PD-GIT-CLONE-01-3
  Scenario: Occupied dest, dest already a git repo, URL with userinfo, --bare / -q / empty url or dest fail without creating or overwriting
    Given occupied dest, dest already a git repo, URL with userinfo, or --bare / -q / empty url or dest
    When GitWritePort.clone_repo is called
    Then the call fails without creating or overwriting dest
    And the Port does not map empty dest to cwd
