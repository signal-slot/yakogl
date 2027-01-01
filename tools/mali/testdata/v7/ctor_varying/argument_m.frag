precision mediump float;
varying mediump vec3 vm;
uniform highp float kh;
uniform highp vec4 uh;
void main() {
    gl_FragColor = vec4(dot(vec4(kh, vm), uh));
}
