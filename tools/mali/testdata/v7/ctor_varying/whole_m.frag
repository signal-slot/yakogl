precision mediump float;
varying mediump vec3 vm;
uniform highp float kh;
void main() {
    gl_FragColor = vec4(kh, vm);
}
