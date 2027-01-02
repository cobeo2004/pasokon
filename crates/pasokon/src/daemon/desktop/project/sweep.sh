# $1: the process group of a server whose shell has ended; $2: tenths of a second before Kill;
# $3: the signal to send first, 0 when the group was told to end already.
# Exits with 3 when something of the group was still there. A living leader means the number is not ours.
kill -s 0 -- "$1" 2>/dev/null && exit 0
kill -s 0 -- "-$1" 2>/dev/null || exit 0
kill -s "$3" -- "-$1" 2>/dev/null
n=0
while [ "$n" -lt "$2" ] && kill -s 0 -- "-$1" 2>/dev/null; do
    sleep 0.1
    n=$((n + 1))
done
kill -s KILL -- "-$1" 2>/dev/null
exit 3
