precision mediump float;
varying mediump float e;
varying mediump float j;
void main()
{
if (log(e * j) * -0.0 + 0.001 >= j) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0);
}
