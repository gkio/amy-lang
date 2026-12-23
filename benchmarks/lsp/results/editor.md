| files | scenario | server | n | median ms | p95 ms | max ms | medians of sessions | failed |
| ---: | --- | --- | ---: | ---: | ---: | ---: | --- | ---: |
| 1 | definition | amy | 500 | 2.41 | 3.46 | 10.49 | 2.17–2.50 | 0 |
| 1 | definition | gopls | 500 | 0.10 | 0.14 | 0.23 | 0.10–0.12 | 0 |
| 1 | definition | rust-analyzer | 500 | 0.08 | 0.13 | 2.64 | 0.07–0.11 | 0 |
| 1 | definition | typescript on bun | 500 | 0.15 | 1.27 | 4.02 | 0.12–0.67 | 0 |
| 1 | edit to matching error | amy | 500 | 2.66 | 4.86 | 17.74 | 2.35–2.97 | 0 |
| 1 | edit to matching error | gopls | 500 | 0.36 | 0.66 | 2.73 | 0.30–0.42 | 0 |
| 1 | edit to matching error | rust-analyzer | 500 | 1.61 | 2.35 | 5.67 | 1.31–1.88 | 0 |
| 1 | edit to matching error | typescript on bun | 125 | 357.07 | 364.54 | 373.05 | 356.57–358.76 | 0 |
| 1 | fix to clear | amy | 500 | 2.53 | 4.59 | 9.80 | 2.26–2.86 | 0 |
| 1 | fix to clear | gopls | 500 | 0.35 | 0.54 | 2.53 | 0.29–0.42 | 0 |
| 1 | fix to clear | rust-analyzer | 500 | 1.56 | 2.20 | 7.41 | 1.28–1.80 | 0 |
| 1 | fix to clear | typescript on bun | 125 | 356.61 | 363.95 | 366.63 | 356.32–358.02 | 0 |
| 1 | hover | amy | 500 | 2.46 | 3.84 | 7.54 | 2.14–2.60 | 0 |
| 1 | hover | gopls | 500 | 0.11 | 0.18 | 0.53 | 0.10–0.17 | 0 |
| 1 | hover | rust-analyzer | 500 | 0.08 | 0.14 | 8.14 | 0.07–0.09 | 0 |
| 1 | hover | typescript on bun | 500 | 0.27 | 1.25 | 4.85 | 0.22–0.70 | 0 |
| 1 | open to first diagnostic | amy | 20 | 5.32 | 5.76 | 6.31 | 4.67–6.31 | 0 |
| 1 | open to first diagnostic | gopls | 20 | 136.65 | 144.40 | 238.51 | 131.39–238.51 | 0 |
| 1 | open to first diagnostic | rust-analyzer | 20 | 2777.36 | 2818.69 | 2831.28 | 2695.39–2831.28 | 0 |
| 1 | open to first diagnostic | typescript on bun | 20 | 359.70 | 370.70 | 377.88 | 357.02–377.88 | 0 |
| 1 | open to first diagnostic, empty cache | gopls | 5 | 270.84 | 388.09 | 388.09 | 223.30–388.09 | 0 |
| 1 | start to first right hover | amy | 20 | 10.10 | 11.38 | 11.64 | 8.61–11.64 | 0 |
| 1 | start to first right hover | gopls | 20 | 163.13 | 191.47 | 276.91 | 155.90–276.91 | 0 |
| 1 | start to first right hover | rust-analyzer | 20 | 599.78 | 615.64 | 997.27 | 444.25–997.27 | 0 |
| 1 | start to first right hover | typescript on bun | 20 | 321.77 | 376.21 | 379.28 | 292.63–379.28 | 0 |
| 1 | start to first right hover, empty cache | gopls | 5 | 325.36 | 423.90 | 423.90 | 246.94–423.90 | 0 |
| 1 | start to initialize | amy | 20 | 4.94 | 5.58 | 6.11 | 3.74–6.11 | 0 |
| 1 | start to initialize | gopls | 20 | 24.95 | 38.11 | 58.76 | 22.81–58.76 | 0 |
| 1 | start to initialize | rust-analyzer | 20 | 42.97 | 45.43 | 49.78 | 41.00–49.78 | 0 |
| 1 | start to initialize | typescript on bun | 20 | 51.04 | 54.04 | 58.16 | 48.69–58.16 | 0 |
| 1 | start to initialize, empty cache | gopls | 5 | 26.26 | 54.42 | 54.42 | 23.55–54.42 | 0 |
| 1 | type and complete | amy | 500 | 5.45 | 7.73 | 11.16 | 5.04–5.89 | 0 |
| 1 | type and complete | gopls | 500 | 0.83 | 1.16 | 8.26 | 0.78–0.88 | 0 |
| 1 | type and complete | rust-analyzer | 500 | 3.55 | 4.71 | 10.15 | 3.17–3.96 | 0 |
| 1 | type and complete | typescript on bun | 500 | 6.04 | 19.89 | 81.90 | 5.18–13.43 | 0 |
| 1 | typing burst to right error | amy | 50 | 2.89 | 5.74 | 5.96 | 2.78–3.12 | 0 |
| 1 | typing burst to right error | gopls | 50 | 0.74 | 1.03 | 1.28 | 0.58–0.81 | 0 |
| 1 | typing burst to right error | rust-analyzer | 50 | 2.22 | 4.56 | 6.91 | 1.80–4.00 | 0 |
| 1 | typing burst to right error | typescript on bun | 50 | 356.43 | 358.98 | 361.48 | 356.24–356.69 | 0 |
| 100 | definition | amy | 500 | 9.72 | 10.66 | 18.93 | 9.51–9.88 | 0 |
| 100 | definition | gopls | 500 | 0.11 | 0.14 | 0.20 | 0.10–0.11 | 0 |
| 100 | definition | rust-analyzer | 500 | 0.07 | 0.12 | 0.20 | 0.07–0.10 | 0 |
| 100 | definition | typescript on bun | 500 | 0.17 | 0.32 | 1.97 | 0.16–0.18 | 0 |
| 100 | edit to matching error | amy | 500 | 10.27 | 12.53 | 18.12 | 10.03–10.44 | 0 |
| 100 | edit to matching error | gopls | 500 | 0.50 | 0.62 | 1.97 | 0.45–0.58 | 0 |
| 100 | edit to matching error | rust-analyzer | 500 | 1.89 | 2.26 | 2.47 | 1.66–2.07 | 0 |
| 100 | edit to matching error | typescript on bun | 125 | 357.65 | 363.92 | 371.40 | 356.84–359.32 | 0 |
| 100 | fix to clear | amy | 500 | 10.17 | 12.70 | 25.19 | 9.94–10.41 | 0 |
| 100 | fix to clear | gopls | 500 | 0.48 | 0.62 | 7.45 | 0.44–0.56 | 0 |
| 100 | fix to clear | rust-analyzer | 500 | 1.88 | 2.23 | 2.80 | 1.62–2.08 | 0 |
| 100 | fix to clear | typescript on bun | 125 | 357.33 | 365.42 | 369.13 | 356.78–359.59 | 0 |
| 100 | hover | amy | 500 | 9.72 | 10.63 | 13.03 | 9.46–9.95 | 0 |
| 100 | hover | gopls | 500 | 0.12 | 0.21 | 1.01 | 0.10–0.17 | 0 |
| 100 | hover | rust-analyzer | 500 | 0.09 | 0.14 | 0.34 | 0.08–0.10 | 0 |
| 100 | hover | typescript on bun | 500 | 0.27 | 1.53 | 9.59 | 0.23–0.33 | 0 |
| 100 | open to first diagnostic | amy | 20 | 17.86 | 22.17 | 22.60 | 16.12–22.60 | 0 |
| 100 | open to first diagnostic | gopls | 20 | 195.09 | 225.25 | 316.48 | 187.61–316.48 | 0 |
| 100 | open to first diagnostic | rust-analyzer | 20 | 2613.26 | 2737.22 | 3015.86 | 2551.31–3015.86 | 0 |
| 100 | open to first diagnostic | typescript on bun | 20 | 567.71 | 631.40 | 639.93 | 540.70–639.93 | 0 |
| 100 | open to first diagnostic, empty cache | gopls | 5 | 337.88 | 366.96 | 366.96 | 327.19–366.96 | 0 |
| 100 | start to first right hover | amy | 20 | 22.14 | 27.25 | 28.84 | 20.07–28.84 | 0 |
| 100 | start to first right hover | gopls | 20 | 223.27 | 265.61 | 340.46 | 210.83–340.46 | 0 |
| 100 | start to first right hover | rust-analyzer | 20 | 617.43 | 670.78 | 1028.81 | 599.96–1028.81 | 0 |
| 100 | start to first right hover | typescript on bun | 20 | 411.03 | 497.99 | 548.01 | 372.02–548.01 | 0 |
| 100 | start to first right hover, empty cache | gopls | 5 | 373.33 | 402.28 | 402.28 | 353.32–402.28 | 0 |
| 100 | start to initialize | amy | 20 | 5.01 | 6.79 | 7.07 | 3.70–7.07 | 0 |
| 100 | start to initialize | gopls | 20 | 24.81 | 36.13 | 41.59 | 23.09–41.59 | 0 |
| 100 | start to initialize | rust-analyzer | 20 | 42.98 | 47.74 | 52.44 | 41.21–52.44 | 0 |
| 100 | start to initialize | typescript on bun | 20 | 52.31 | 58.50 | 70.20 | 49.18–70.20 | 0 |
| 100 | start to initialize, empty cache | gopls | 5 | 27.32 | 64.10 | 64.10 | 25.99–64.10 | 0 |
| 100 | type and complete | amy | 500 | 16.05 | 18.14 | 32.68 | 15.94–16.29 | 0 |
| 100 | type and complete | gopls | 500 | 1.14 | 1.40 | 2.90 | 1.04–1.30 | 0 |
| 100 | type and complete | rust-analyzer | 500 | 4.04 | 4.89 | 6.56 | 3.80–4.38 | 0 |
| 100 | type and complete | typescript on bun | 500 | 6.20 | 8.78 | 23.29 | 5.64–6.47 | 0 |
| 100 | typing burst to right error | amy | 50 | 10.54 | 12.22 | 24.03 | 10.43–11.75 | 0 |
| 100 | typing burst to right error | gopls | 50 | 1.12 | 3.71 | 4.86 | 0.91–1.55 | 0 |
| 100 | typing burst to right error | rust-analyzer | 50 | 2.52 | 5.75 | 6.75 | 2.13–3.17 | 0 |
| 100 | typing burst to right error | typescript on bun | 50 | 357.75 | 366.87 | 370.04 | 357.08–361.96 | 0 |

| files | server | idle MB | peak MB | after closing MB | largest process it waited for MB | CPU s | processes |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1 | amy | 6.7 | 10.7 | 6.8 | 4.4 | 8.71 | amy, amy, amy |
| 1 | rust-analyzer | 604.3 | 605.0 | 605.0 | 589.2 | 14.28 | rust-analyzer, rust-analyzer-proc-macro-srv, rust-analyzer-proc-macro-srv |
| 1 | gopls | 197.9 | 289.9 | 290.0 | 165.4 | 6.76 | gopls, gopls |
| 1 | typescript on bun | 535.0 | 537.3 | 537.4 | 40.6 | 2.67 | bun, bun, bun, bun |
| 100 | amy | 6.8 | 15.2 | 7.0 | 8.2 | 6.72 | amy, amy, amy |
| 100 | rust-analyzer | 604.3 | 604.8 | 604.8 | 588.3 | 13.36 | rust-analyzer, rust-analyzer-proc-macro-srv, rust-analyzer-proc-macro-srv |
| 100 | gopls | 105.8 | 194.8 | 194.8 | 166.2 | 8.00 | gopls, gopls |
| 100 | typescript on bun | 560.5 | 563.6 | 563.7 | 40.4 | 2.96 | bun, bun, bun, bun |

| edits | server MB | with idle processes MB | live objects | live KB |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 2.89 | 6.64 | 230 | 37.1 |
| 500 | 3.11 | 6.86 | 230 | 37.1 |
| 1000 | 3.12 | 6.88 | 230 | 37.1 |
| 1500 | 3.12 | 6.88 | 230 | 37.1 |
| 2000 | 3.12 | 6.88 | 230 | 37.1 |
| 2500 | 3.12 | 6.88 | 230 | 37.1 |
| 3000 | 3.12 | 6.88 | 230 | 37.1 |
| 3500 | 3.12 | 6.88 | 230 | 37.1 |
| 4000 | 3.12 | 6.88 | 230 | 37.1 |
| 4500 | 3.12 | 6.88 | 230 | 37.1 |
| 5000 | 3.12 | 6.88 | 230 | 37.1 |
| 5500 | 3.12 | 6.88 | 230 | 37.1 |
| 6000 | 3.12 | 6.88 | 230 | 37.1 |
| 6500 | 3.12 | 6.88 | 230 | 37.1 |
| 7000 | 3.12 | 6.88 | 230 | 37.1 |
| 7500 | 3.12 | 6.88 | 230 | 37.1 |
| 8000 | 3.12 | 6.88 | 230 | 37.1 |
| 8500 | 3.12 | 6.88 | 230 | 37.1 |
| 9000 | 3.12 | 6.88 | 230 | 37.1 |
| 9500 | 3.12 | 6.88 | 230 | 37.1 |
| 10000 | 3.12 | 6.88 | 230 | 37.1 |
