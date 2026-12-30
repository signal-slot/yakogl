precision mediump float;
varying vec4 v;
vec2 f(vec2 a) { return a * 0.5; }
void main() {
    mat2 m = mat2(0.8, 0.6, -0.6, 0.8);
    vec2 k = f((mat2(0.8, 0.6, -0.6, 0.8) + mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5))) * vec2(1.0, 2.0));
    gl_FragColor = vec4(m * v.xy + k, v.zw);
}
