#Requires -Version 7.3
# One command catalog for help, completion and dispatch.

$global:RimCommands = [ordered]@{
    help = @{ Summary = 'Show the command reference'; Options = @() }
    doctor = @{ Summary = 'Inspect the local toolchain'; Options = @() }
    audit = @{ Summary = 'Check source encoding and dependency policy'; Options = @() }
    status = @{ Summary = 'Show version, source size and Git state'; Options = @() }
    assign = @{ Summary = 'Name the next minor version without building'; Options = @() }
    build = @{
        Summary = 'Build executables; release builds are published'
        Options = @('dev', 'release', '--variant=gui', '--variant=console', '--variant=all', '--assign=', '--ignore-increment')
    }
    check = @{ Summary = 'Check the code without linking'; Options = @('dev', 'release', '--variant=gui', '--variant=console', '--variant=all') }
    test = @{ Summary = 'Run host checks, cargo test, or both'; Options = @('tools', 'rust', 'all') }
    ci = @{
        Summary = 'Run the gates and publish one release version'
        Options = @('audit', 'tools', 'test', 'build', '--variant=gui', '--variant=console', '--variant=all', '--assign=', '--ignore-increment')
    }
    trace = @{ Summary = 'Inspect command traces'; Options = @('last', 'list') }
    alias = @{ Summary = 'List, save, or remove user aliases'; Options = @('remove') }
    clean = @{ Summary = 'Remove generated directories with confirmation'; Options = @('target', 'traces', 'publish', '--yes') }
}

$global:Aliases = @{
    b = 'build'; c = 'check'; t = 'test'; s = 'status'; h = 'help'
    q = 'exit'; tr = 'trace'; a = 'alias'; cl = 'clean'; cls = 'clear'; '!!' = 'repeat'
}