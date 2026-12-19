precision mediump float;
uniform vec4 u;
varying vec4 x;
void main(void)
{
    gl_FragColor = floor(u);
}
