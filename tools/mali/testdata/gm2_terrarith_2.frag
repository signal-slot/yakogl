precision mediump float;
varying vec4 x;
void main(void)
{
    gl_FragColor = mod(x * 5.0 + 0.5, 37.0);
}
