attribute highp vec4 a; attribute mediump vec4 b; varying highp vec4 v; varying mediump vec4 w;
void main() {
    v = a;
    w = b;
    gl_Position = a;
}
