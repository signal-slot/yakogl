attribute vec4 a;
attribute vec4 b;
varying mediump vec3 vm;
varying highp vec4 vh;
void main() {
    vm = b.xyz;
    vh = b;
    gl_Position = a;
}
