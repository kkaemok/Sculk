// Build inside the pinned Wings checkout. This test helper invokes exactly
// the same filesystem operation as Wings' check_permissions_on_boot preflight.
package main

import (
	"log"
	"os"
	"strconv"

	"github.com/pterodactyl/wings/config"
	"github.com/pterodactyl/wings/server/filesystem"
)

func main() {
	if len(os.Args) == 7 && os.Args[1] == "panel-release" && os.Args[2] == "probe" {
		if os.Geteuid() == 0 {
			log.Fatal("the release binary probe ran as root")
		}
		return
	}
	if len(os.Args) != 4 || os.Geteuid() != 0 {
		log.Fatal("use wings-permissions VOLUME UID GID as the Wings-side fixture user")
	}
	uid, uerr := strconv.Atoi(os.Args[2])
	gid, gerr := strconv.Atoi(os.Args[3])
	if uerr != nil || gerr != nil || uid < 1 || gid < 1 {
		log.Fatal("use a non-root fixture UID and GID")
	}
	settings := new(config.Configuration)
	settings.Token.Token = "sculk-wings-offline-fixture"
	settings.System.User.Uid = uid
	settings.System.User.Gid = gid
	config.Set(settings)
	fs, err := filesystem.New(os.Args[1], 0, nil)
	if err != nil {
		log.Fatal(err)
	}
	if err = fs.Chown("/"); err != nil {
		log.Fatal(err)
	}
}
