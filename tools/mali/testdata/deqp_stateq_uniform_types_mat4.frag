uniform highp mat4 uniformValue;
void main (void)
{
    gl_FragColor = vec4(float(uniformValue[0][0]));
}
