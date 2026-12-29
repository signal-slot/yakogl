precision mediump float;

invariant varying float x0;

 uniform float x1;

void main()
{
    float result = x0 + x1;
    gl_FragColor = vec4(result, result, result, 1.0);
}
