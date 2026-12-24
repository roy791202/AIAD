Feature: Approval-gated GitWritePort.clone_repo
  Background:
    Given GitWritePort adapters

  @PD-GIT-CLONE-01-1
  Scenario: Denied approval does not clone
    Given an empty destination directory
    When GitWritePort.clone_repo is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the destination has no .git and no cloned files

  @PD-GIT-CLONE-01-2
  Scenario: Approved clone copies a remote into an empty directory
    Given a reachable local source repository and an empty destination
    When GitWritePort.clone_repo is called with granted approval
    Then a non-bare clone exists at dest
    And HEAD is attached to a local branch
    And the command is git clone --progress -- <url> <dest>
    And no --bare, --mirror, --recurse-submodules, or force runs

  @PD-GIT-CLONE-01-3
  Scenario: Occupied dest, embedded credentials, and option-like names fail honestly
    Given dest is non-empty or already a git repo, or url contains userinfo, or dest/url is --bare / -q / empty
    When GitWritePort.clone_repo is called
    Then the call fails without creating or overwriting a repository
    And GitWritePort.clone_repo with empty url or dest fails without mutation
    And host git_write_clone may not map empty dest to cwd without a separate host scenario
