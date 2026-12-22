# Taubi - Local-First Chat Mirror (Experimental) 

Taubi is an experimental chat client designed to explore the concept of mirroring conversations 1:1 onto the local filesystem. Instead of relying on a proprietary database, Taubi treats simple text files and local folders as the source of truth, allowing users to own and edit their chat history with any plain-text editor.

This project is currently a prototype to see if this approach has real-world utility or is simply a curious way to handle logs.

##  Installation

```bash
# Clone the repository
git clone https://github.com/user/taubi.git
cd taubi

# Install dependencies
npm install

# Run in development mode
npm run tauri dev
```

##  Current Features (Experimental)

Taubi is for those interested in a transparent, local-first approach to chat archiving.

###  Capabilities
- **Flexible Connectivity**: Connect any `.txt` file or folder from any location on your hard drive.
- **Real-Time Sync**: Uses a filesystem watcher to detect changes. Edits made in an external editor appear in the UI.
- **Basic Pagination**: Handles chat histories using simple pagination.
- **Media Handling**:
    - **PDF Previews**: Experimental generation of JPG previews for PDF files.
    - **Image Viewer**: Fullscreen overlay with basic zoom and pan.
    - **OS Integration**: Basic "Open with default program" and "Reveal in folder" functionality.
- **Input Methods**:
    - **Drag & Drop**: Drag files from your OS into the chat to mirror them.
    - **Clipboard Pasting**: Paste files directly from your clipboard.
- **Integrity Checks**:
    - **Invalid Line Detection**: Highlights non-conforming lines in red.
    - **Chronology Tracking**: Highlights out-of-order messages in yellow.
- **Organization**: Basic custom sorting (Alphabetical, Newest, or Manual Drag & Drop).

###  The Programmatic Bridge: Taubpy

Taubi is designed as part of an experiment. Through its sister project, **Taubpy**, you can interact with your chats programmatically via Python.

**Experimental Workflow:**
- **Automated Logging**: Use `taubpy` to log AI agent thoughts or system logs directly into a Taubi chat.
- **Rich Visuals**: `taubpy` can post Matplotlib plots as images.
- **Monitoring**: Use the Taubi GUI to monitor script progress in real-time.

## ️ Architecture (Prototype)
Taubi uses a decoupled architecture: a Svelte 5 frontend and a Rust (Tauri) backend managing filesystem operations.

### Tech Stack:
- **Frontend**: Svelte 5 (Runes), Vite.
- **Backend**: Rust (Tauri).
- **Storage**: 
    - **Chats**: Plain text files (`messages.txt`) in the format: `[YYYY-MM-DD HH:MM:SS] Sender: Message`.
    - **Manifest**: `connected_chats.json`.

##  Credits & Collaboration
This project is a collaboration between a human creator and **Hermes**, an AI agent by Nous Research (powered by google/gemma-4-31B-it).