attribute highp vec4 a;
attribute highp vec4 b;
varying highp vec4 v;
varying highp vec4 w;
void main() {
gl_Position = a;
v = a;
w = b;
}
