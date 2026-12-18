CREATE SCHEMA shop;
CREATE TABLE shop.products(a int,b int, PRIMARY KEY(b,a));
CREATE TABLE public.items(id int PRIMARY KEY,parent int REFERENCES public.items, a int,b int,FOREIGN KEY(b,a) REFERENCES shop.products(b,a));
CREATE TABLE empty_table();
