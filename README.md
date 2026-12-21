# Taubi - Local-First Chat Mirror 💬

Taubi is a specialized chat client designed to mirror conversations 1:1 onto the local filesystem. Instead of relying on a proprietary database, Taubi treats simple text files and local folders as the source of truth, allowing users to own, archive, and edit their chat history with any plain-text editor.

## 🚀 Installation

```bash
# Clone the repository
git clone https://github.com/user/taubi.git
cd taubi

# Install dependencies
npm install

# Run in development mode
npm run tauri dev
```

## 📖 Usage & Features

Taubi is built for users who want a transparent, local-first approach to chat archiving. It doesn't just "export" chats; it mirrors them.

### 🌟 Key Capabilities

- **Flexible Connectivity**: Connect any `.txt` file or folder from any location on your hard drive.
- **Real-Time Sync**: Uses a filesystem watcher to detect changes. Edits made in an external editor appear in the UI instantly.
- **High-Performance Chat**: Efficiently handles massive chat histories using pagination and infinite scrolling.
- **Rich Media Handling**:
    - **Automatic PDF Previews**: Generates and caches JPG previews for PDF files, making them instantly browsable.
    - **Advanced Image Viewer**: Fullscreen overlay with zoom, pan, and keyboard navigation (Arrow keys for next/prev).
    - **OS Integration**: One-click "Open with default program" and "Reveal in folder" for any attachment.
- **Modern Input**:
    - **Drag & Drop**: Simply drag files from your OS into the chat to mirror them.
    - **Clipboard Pasting**: Paste files directly from your clipboard into the conversation.
- **Data Integrity**:
    - **Invalid Line Detection**: Non-conforming lines are highlighted in red to ensure no data is hidden.
    - **Chronology Tracking**: Out-of-order messages are highlighted in yellow.
- **Organization**: Custom sorting (Alphabetical, Newest, or Manual Drag & Drop) with persistence.

### 🛠 The Programmatic Bridge: Taupy

Taubi is not just a viewer; it is an ecosystem. Through its sister project, **Taupy**, you can interact with your chats programmatically via Python.

**How they work together:**
- **Automated Logging**: Use `taupy` in your Python scripts to log AI agent thoughts, data analysis results, or system logs directly into a Taubi chat.
- **Rich Visuals**: `taupy` can automatically post Matplotlib plots as images.
- **Human-in-the-Loop**: You can monitor your script's progress in real-time using the Taubi GUI and "reply" to the script by typing in the app, which the script can then read.

This transforms a static log file into an interactive, rich-media conversation.

## ⚙️ Architecture
Taubi follows a decoupled architecture where the frontend is a thin view layer and the Rust backend manages filesystem operations.

### Tech Stack:
- **Frontend**: Svelte 5 (Runes), Vite.
- **Backend**: Rust (Tauri), `notify` crate for FS watching, `serde` for manifest handling.
- **Storage**: 
    - **Chats**: Plain text files (`messages.txt`) using the format: `[YYYY-MM-DD HH:MM:SS] Sender: Message`.
    - **Manifest**: `connected_chats.json` mapping chat IDs to absolute paths.

### Key Source Files:
- **Backend (`src-tauri/src/lib.rs`)**: The core engine implementing Tauri commands for FS operations, the image proxy, and the watcher.
- **Chat View (`src/routes/chat/[id]/+page.svelte`)**: Handles message rendering, PDF preview logic, and the advanced image viewer.
- **Capabilities (`src-tauri/capabilities/default.json`)**: Defines the security boundary and filesystem permissions.

## 🤝 Credits & Collaboration
This project is a collaborative effort between the vision and guiding hand of the human creator and **Hermes**, an AI agent developed by Nous Research.

- **The User** provided the concept, the core requirements, the final verification, and the overall direction.
- **Hermes** handled the technical architecture, the implementation in Rust and Python, debugging, and the automation of the build and release pipelines.

