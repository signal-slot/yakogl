precision mediump float;
varying vec4 v;

void main() {
    gl_FragColor = v * vec4(mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5))[0],
                        vec2(1.0, 2.0) * mat2(cos(0.5), 0.6, -0.6, 0.8));
}
