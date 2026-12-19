precision mediump float;
uniform vec4 u;
varying vec4 x;
void main(void)
{
    gl_FragColor = floor(x.x > 0.5 ? x : u);
}
