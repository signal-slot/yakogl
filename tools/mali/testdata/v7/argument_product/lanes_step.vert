precision mediump float;
attribute highp vec4 a;
attribute highp vec4 b;
varying highp vec4 v;
varying mediump vec4 w;
void main() {
gl_Position = vec4(1.0);
v = a;
w = b;
}
