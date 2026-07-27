# `vrp-check`

`vrp-check` is a toolkit that can be used to run benchmarks, verify solutions and inspect instances of the Capacitated Vehicle Routing Problem ([CVRP](https://en.wikipedia.org/wiki/Vehicle_routing_problem)).

This repository does not contain an implementation of a solver of the CVRP and uses a user-provided solver adhering to the specification outlined below instead.

## Features

### Benchmarking

This program is capable of running the provided solver on multiple instances while 
- passing arbitrary arguments to the solver (including preset seeds for randimsed solvers),
- measuring peak RAM usage,
- measuring the total runtime as well as the runtime of specific steps of the algorithm,
- writing a summary of the benchmark results to file and invoking a third program (e.g. a Python script) to plot or further inspect the results.

### GUI

![A screenshot of the GUI while solving the instance Flanders2 of the Belgium dataset, introduced by [Arnold et al. in 2019](https://www.sciencedirect.com/science/article/abs/pii/S0305054819300668)](examples/gui-screenshot.png)

This program includes a GUI capable of visualizing
- instances of the CVRP
- solutions of the CVRP,
- arbitrary scalar data associated with each node of the instance. 

The GUI can show the live output of a running solver and its visuals can be modified using `vrp-check.toml` (see [Configuration](#configuration)).

### Configuration

It can be useful to set the solver, plotter, or graphical settings once in a configuration file. This can be done by creating a file `vrp-check.toml` in the root directory of your project and configuring this program there.

An example configuration can be found [here](examples/vrp-check.toml).

## Solver Output

The output of the solver is expected contain any number of the following elements:
- **Solutions**: Solutions begin with a line `OBJECTIVE <objective>` where `<objective>` is the objective function value achieved by the solution. Following this line, any number of lines `ROUTE <route-number> <node>+` are accepted. By convention, the first and last node of each route should be the depot. At the end of the solution a new line or `<EOF>` are expected.
- **Statistics**: The solver may emit arbitrary text between the lines `BEGIN-STATISTICS <name>` and `END-STATISTICS`. These lines are ignored internally but may contain useful information for other processes.
- **Node data**: The solver may emit arbitrary scalar data for each node within a block beginning with the line `BEGIN-NODE-DATA <name>` and ending with the line `END-NODE-DATA`. The lines between those have to follow the TSV format with the first column being named `node` and containing the ids of the nodes for which data is provided.
- **Bench labels**: Lines adhering to the format `BENCH-LABEL <label-name>` are treated as labels for benchmarking. The times at which such lines were emitted by the solver are recorded and stored.
- **Comments**: Lines beginning with the literal `COMMENT` are ignored.