uniform highp vec4 uniformValue;
void main (void)
{
    gl_FragColor = vec4(uniformValue.x);
}
