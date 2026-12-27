Feature: Approval-gated GitWritePort.config_unset
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-CONFIG-UNSET-01-1
  Scenario: Denied approval does not unset local config
    Given a repository whose local core.fileMode is set
    When config_unset is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .git/config still has that key

  @PD-GIT-CONFIG-UNSET-01-2
  Scenario: Approved config_unset removes one local key
    Given a local repository with user.signingkey set locally
    When config_unset is called with granted approval and key user.signingkey
    Then git config --local --unset -- user.signingkey runs
    And git config --local --get user.signingkey fails as missing
    And no --global, --system, --worktree, --file, --remove-section, or credential helper writes run

  @PD-GIT-CONFIG-UNSET-01-3
  Scenario: Missing keys, forbidden names, and option-like keys fail honestly
    Given a local repository
    When config_unset is called with an empty key, --global, --system, credential.helper, user.name, user.email, or option-like keys
    Then the call fails without mutating .git/config
    And user.name and user.email stay unchanged (those go through set_identity)
