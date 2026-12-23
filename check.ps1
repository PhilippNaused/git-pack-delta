#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '6.2.0' }

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$PesterPreference = New-PesterConfiguration
$PesterPreference.Run.SkipRemainingOnFailure = 'Run'
$PesterPreference.TestDrive.Enabled = $false
# cspell:words powerset

Describe 'cargo' {

  It 'fmt' {
    cargo fmt --all
  }

  It 'cspell' {
    cspell .
  }

  Context 'profile: <profile>' -ForEach @(
    @{ "profile" = 'dev' }
    @{ "profile" = 'release' }
  ) {

    It 'build' {
      cargo hack --feature-powerset build --all-targets --profile $profile | Out-Default
    }

    It 'clippy' {
      cargo hack --feature-powerset clippy --all-targets --no-deps --profile $profile -- --deny warnings | Out-Default
    }

    It 'test' {
      cargo hack --feature-powerset test --profile $profile --quiet | Out-Default
    }
  }

  It 'doc' {
    cargo hack --feature-powerset doc --no-deps -p git-pack-delta | Out-Default
  }
}
