CC		= gcc
CCOPTS		= -O6 -Dserver
LIBS		= -lncurses -lmsql
INCLUDE		= -I/usr/include/ncurses -I$(MSQLDIR)/include -I../../include
OBJS		= masqd.o msql.o

all:		masqd install

masqd:		$(OBJS)
		$(CC) $(OBJS) -o masqd -L$(MSQLDIR)/lib $(LIBS)

masqd.o:		
		$(CC) $(CCOPTS) $(INCLUDE) -c masqd.c

msql.o:	
		$(CC) $(CCOPTS) $(INCLUDE) -c ../masqtool/msql.c

clean:
		rm -f *~ *.o core masqtool

install:
		strip masqd
		rm -f *~ *.o core
		mv masqd ../../bin
