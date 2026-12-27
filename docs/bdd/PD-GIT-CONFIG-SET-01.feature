Feature: Approval-gated GitWritePort.config_set
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-CONFIG-SET-01-1
  Scenario: Denied approval does not write local config
    Given a repository whose local core.fileMode is unset or already recorded
    When config_set is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .git/config is unchanged

  @PD-GIT-CONFIG-SET-01-2
  Scenario: Approved config_set writes one local key
    Given a local repository
    When config_set is called with granted approval, key user.signingkey, and a non-empty value
    Then git config --local -- user.signingkey <value> runs
    And git config --local --get user.signingkey returns that value
    And no --global, --system, --worktree, --file, --unset, --remove-section, or credential helper writes run

  @PD-GIT-CONFIG-SET-01-3
  Scenario: Forbidden keys, empty values, and option-like names fail honestly
    Given a local repository
    When config_set is called with empty key or value, --global, --system, credential.helper, http.extraHeader, or option-like keys
    Then the call fails without mutating .git/config
    And user.name and user.email stay unchanged (those go through set_identity)
