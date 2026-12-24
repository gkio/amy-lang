const show = () => { document.querySelector("#self").textContent = "self 1" }
show()
if (import.meta.hot) import.meta.hot.accept()
