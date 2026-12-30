attribute highp vec4 a;
attribute highp vec4 b;
attribute highp vec4 pos;
varying highp vec4 v;
varying mediump vec4 w;
void main() {
v = a;
w = b;
gl_Position = pos;
}
