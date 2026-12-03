# CLI architecture

```mermaid
flowchart TD
    Args[OS argv] --> Clap[Clap command and option parser]
    Clap --> Select{Command}
    Select --> Cap[capabilities]
    Select --> Probe[probe: bounded prefix reader]
    Select --> XML[xml-probe: bounded UTF-8 XML inspection]
    Select --> Plan[plan]
    Select --> Convert[convert]
    Cap --> Engine[Engine transport trait]
    Plan --> Engine
    Convert --> Engine
    Engine --> Facade[Production FacadeEngine]
    Engine --> Inspect[No-facade InspectionOnlyEngine]
    Facade --> Actual[Real sibling omniattach crate]
    Actual --> Bundle[Bundle owns scratch data]
    Bundle --> Export[Export to new durable directory]
    Export --> JSON[Success envelope on stdout]
    Probe --> JSON
    XML --> JSON
    Cap --> JSON
    Plan --> JSON
    Runtime[Shared cancellation and policy] --> Facade
    Progress[Facade progress] --> Stderr[stderr NDJSON]
    Errors[Typed CLI errors and exit codes] --> Stderr
```

```mermaid
sequenceDiagram
    participant RagDBMan
    participant CLI
    participant Facade
    participant Disk
    RagDBMan->>CLI: argv, no shell, no implicit network
    CLI->>CLI: validate options and new output destination
    CLI->>Facade: configured request and execution context
    Facade-->>CLI: owned conversion bundle
    CLI->>Disk: bundle.export(new_directory)
    alt Export succeeds
        Disk-->>CLI: manifest.json and declared assets durable
        CLI-->>RagDBMan: one JSON success on stdout, exit 0
    else Conversion or export fails
        CLI-->>RagDBMan: JSON error on stderr, nonzero exit
    end
```

## Boundaries

`args.rs` owns argv. `service.rs` owns request building, dispatch and the Engine interface. `facade.rs` is the only bridge to the `omniattach` facade. `tables.rs` implements the `pdf-tables`, `pdf-table`, `pdf-tables-all` and `pdf-equations` commands through the facade's documents re-export. `probe.rs`/`xml.rs` provide inspection without conversion. `error.rs` maps errors to stable codes and exit codes. `runtime.rs` holds the cancellation state; `main.rs`, not the library, installs signal handling.

Only the facade converts files; the CLI has no conversion code of its own. Inspection-only builds (no `facade` feature) advertise `conversion_enabled: false`. The default features enable the facade.

The capability output describes registered contracts, never installed tool health. Registering external contracts is separate from conversion permission. XML path statistics use their own CLI schema (`omniattach-cli/xml-probe/0.1`).
