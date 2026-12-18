"""Compare these SQLAlchemy declarations with the built-in demo shop."""
import sqlalchemy as sa
from sqlalchemy.orm import DeclarativeBase


class Base(DeclarativeBase):
    metadata = sa.MetaData(schema="shop")


class Customer(Base):
    __tablename__ = "customers"
    __table_args__ = {"schema": "shop"}
    id = sa.Column(sa.BigInteger, sa.Identity(), primary_key=True)
    name = sa.Column(sa.Text, nullable=False)
    email = sa.Column(sa.String(255), nullable=False)
    phone = sa.Column(sa.String(30), comment="Телефон для доставки")


class Order(Base):
    __tablename__ = "orders"
    __table_args__ = {"schema": "shop"}
    id = sa.Column(sa.BigInteger, sa.Identity(), primary_key=True)
    customer_id = sa.Column(sa.BigInteger, sa.ForeignKey("shop.customers.id"), nullable=False)
    status = sa.Column(sa.String, nullable=False)
    created_at = sa.Column(sa.DateTime(timezone=True), nullable=False)
    total = sa.Column(sa.Numeric, nullable=False)
    delivery_date = sa.Column(sa.Date)


class Product(Base):
    __tablename__ = "products"
    __table_args__ = {"schema": "shop"}
    id = sa.Column(sa.BigInteger, sa.Identity(), primary_key=True)
    sku = sa.Column(sa.String, nullable=False)
    title = sa.Column(sa.Text, nullable=False)
    price = sa.Column(sa.Numeric, nullable=False)


class Item(Base):
    __tablename__ = "order_items"
    __table_args__ = {"schema": "shop"}
    id = sa.Column(sa.BigInteger, sa.Identity(), primary_key=True)
    order_id = sa.Column(sa.BigInteger, sa.ForeignKey("shop.orders.id"), nullable=False)
    product_id = sa.Column(sa.BigInteger, sa.ForeignKey("shop.products.id"), nullable=False)
    quantity = sa.Column(sa.Integer, nullable=False)


class Payment(Base):
    __tablename__ = "payments"
    __table_args__ = {"schema": "shop"}
    id = sa.Column(sa.BigInteger, sa.Identity(), primary_key=True)
    order_id = sa.Column(sa.BigInteger, sa.ForeignKey("shop.orders.id"), nullable=False)
    amount = sa.Column(sa.Numeric, nullable=False)
    paid_at = sa.Column(sa.DateTime(timezone=True))


class Stock(Base):
    __tablename__ = "inventory"
    __table_args__ = {"schema": "shop"}
    id = sa.Column(sa.BigInteger, sa.Identity(), primary_key=True)
    product_id = sa.Column(sa.BigInteger, sa.ForeignKey("shop.products.id"), nullable=False)
    location = sa.Column(sa.Text, nullable=False)
    stock = sa.Column(sa.Integer, nullable=False)


class Delivery(Base):
    __tablename__ = "deliveries"
    __table_args__ = {"schema": "shop"}
    id = sa.Column(sa.BigInteger, sa.Identity(), primary_key=True)
    order_id = sa.Column(sa.BigInteger, sa.ForeignKey("shop.orders.id"), nullable=False)
    tracking_number = sa.Column(sa.Text)
