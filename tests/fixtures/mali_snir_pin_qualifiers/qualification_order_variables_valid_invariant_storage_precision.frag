precision mediump float;

invariant varying lowp float x0;

 uniform mediump float x1;

void main()
{
    float result = x0 + x1;
    gl_FragColor = vec4(result, result, result, 1.0);
}
