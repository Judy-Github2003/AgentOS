# Windows x64 desktop runtime

This package uses the unmodified dynamically linked runtime components of Qt 6.9.3, PySide6 Essentials 6.9.3 and Shiboken6 6.9.3. Qt for Python and the Qt modules in this package are used under GNU LGPL version 3. The LGPL and the GPL it incorporates accompany this notice. The libraries are separate files in python/Lib/site-packages and may be replaced with compatible versions. Users may modify and reverse engineer those components for debugging such modifications.

Relevant versioned source distributions and notices are available from the publishers.

- [Qt 6.9.3 sources including qtbase, qtsvg, qtimageformats and qttranslations](https://download.qt.io/archive/qt/6.9/6.9.3/submodules/)
- [Qt for Python 6.9.3 sources including Shiboken](https://download.qt.io/official_releases/QtForPython/pyside6/PySide6-6.9.3-src/)
- [Qt 6.9 third-party component notices](https://doc.qt.io/qt-6.9/licenses-used-in-qt.html)
- [Qt for Python licensing](https://doc.qt.io/qtforpython-6/licenses.html)

CPython 3.13.12 is distributed under the Python Software Foundation license in python/LICENSE.txt. The binary distribution is the [official embeddable package](https://www.python.org/ftp/python/3.13.12/python-3.13.12-embed-amd64.zip). The embedded search path is restricted to this package and its parent directory. The Python binding layer creates COM automation bindings in memory.

The original license files and package metadata of selected wheels are retained alongside their code under python/Lib/site-packages. The build includes the core speech I/O module and does not include any speech or vision model weights. Qt and other packages are trimmed to the modules required by the desktop assistant, with no binary patches. See wheels.lock.json for the individual wheel names and SHA-256 hashes.

The bundled libraries should be reviewed with their corresponding source and notices before redistribution outside the local test environment.