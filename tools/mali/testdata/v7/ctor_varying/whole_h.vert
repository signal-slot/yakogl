attribute vec4 a;
attribute vec4 b;
varying mediump vec3 vm;
void main() {
    vm = b.xyz;
    gl_Position = a;
}
