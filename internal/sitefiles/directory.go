package sitefiles

import (
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
)

// A saved copy is a directory holding every distinct body, named by its
// SHA-256 hash, and an index of every path's status, headers and body. Files
// can't be named by path: some ASA match IDs differ only in case, which a Mac's
// disk ignores, so one match's page would overwrite another's.
const (
	bodiesDirectory = "bodies"
	indexFile       = "site.json"
)

type indexEntry struct {
	File
	// Hash names the body under bodiesDirectory.
	Hash string `json:"sha256"`
}

// Write saves the site in directory, which it creates. The directory must not
// exist, so files of an earlier copy never mix with this one's.
func (s Site) Write(directory string) (err error) {
	if err := os.Mkdir(directory, 0o750); err != nil {
		return fmt.Errorf("create the copy's directory: %w", err)
	}
	root, err := os.OpenRoot(directory)
	if err != nil {
		return err
	}
	defer func() { err = errors.Join(err, root.Close()) }()
	if err := root.Mkdir(bodiesDirectory, 0o750); err != nil {
		return err
	}

	index := make(map[string]indexEntry, len(s))
	written := map[string]bool{}
	for sitePath, file := range s {
		hash := fmt.Sprintf("%x", sha256.Sum256(file.Body))
		index[sitePath] = indexEntry{File: file, Hash: hash}
		if written[hash] {
			continue
		}
		written[hash] = true
		if err := root.WriteFile(path.Join(bodiesDirectory, hash), file.Body, 0o600); err != nil {
			return fmt.Errorf("save %s: %w", sitePath, err)
		}
	}
	// encoding/json sorts the paths.
	body, err := json.MarshalIndent(index, "", "  ")
	if err != nil {
		return err
	}
	return root.WriteFile(indexFile, append(body, '\n'), 0o600)
}

// Read loads a copy that Write saved.
func Read(directory string) (_ Site, err error) {
	root, err := os.OpenRoot(directory)
	if err != nil {
		return nil, err
	}
	defer func() { err = errors.Join(err, root.Close()) }()
	files := root.FS()
	body, err := fs.ReadFile(files, indexFile)
	if err != nil {
		return nil, fmt.Errorf("%s is not a saved site: %w", directory, err)
	}
	var index map[string]indexEntry
	if err := json.Unmarshal(body, &index); err != nil {
		return nil, fmt.Errorf("read %s: %w", indexFile, err)
	}
	site := make(Site, len(index))
	for sitePath, entry := range index {
		if entry.Body, err = fs.ReadFile(files, path.Join(bodiesDirectory, entry.Hash)); err != nil {
			return nil, fmt.Errorf("read %s: %w", sitePath, err)
		}
		site[sitePath] = entry.File
	}
	return site, nil
}
