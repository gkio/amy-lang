fetch(`http://localhost:${process.env.PORT}`).then((answer) => process.exit(answer.ok ? 0 : 1))
