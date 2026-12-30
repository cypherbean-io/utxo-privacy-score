const { invoke } = window.__TAURI__.core;

const address = document.querySelector("#address");
const certificate = document.querySelector("#certificate");
const connect = document.querySelector("#connect");
const answer = document.querySelector("#answer");

// Rust refuses certificate files over 64,000 bytes. Reading a little more is enough for it to
// notice, and a huge file is never loaded.
const READ_AT_MOST = 65_536;

// The start of the picked file. Without a file, or with one that can't be read, the text is empty,
// and Rust answers that it needs a certificate.
async function pickedText() {
  const file = certificate.files[0];
  return file ? file.slice(0, READ_AT_MOST).text().catch(() => "") : "";
}

connect.addEventListener("click", async () => {
  connect.disabled = true;
  answer.textContent = "";
  try {
    answer.textContent = await invoke("connect", {
      address: address.value,
      certificate: await pickedText(),
    });
  } finally {
    connect.disabled = false;
  }
});
