uniform highp float uniformValue[2];
void main (void)
{
    gl_FragColor = vec4(uniformValue[1]);
}
