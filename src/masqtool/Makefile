CC		= gcc
CCOPTS		= -O6 -Dclient
LIBS		= -lncurses -lmsql
INCLUDE		= -I/usr/include/ncurses -I$(MSQLDIR)/include -I../../include
OBJS		= mask.o masqtool.o msql.o screen.o readdata.o connect.o

all:		masqtool install

masqtool:	$(OBJS)
		$(CC) $(OBJS) -o masqtool -L$(MSQLDIR)/lib $(LIBS)

mask.o:		
		$(CC) $(CCOPTS) $(INCLUDE) -c mask.c

masqtool.o:
		$(CC) $(CCOPTS) $(INCLUDE) -c masqtool.c

msql.o:	
		$(CC) $(CCOPTS) $(INCLUDE) -c msql.c

screen.o:
		$(CC) $(CCOPTS) $(INCLUDE) -c screen.c
readdata.o:
		$(CC) $(CCOPTS) $(INCLUDE) -c readdata.c

connect.o:
		$(CC) $(CCOPTS) $(INCLUDE) -c connect.c

clean:
		rm -f *~ *.o core masqtool

install:
		strip masqtool
		rm -f *~ *.o core
		mv masqtool ../../bin
